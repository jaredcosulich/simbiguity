//! # simbiguity-plants
//!
//! Deterministic botanical growth and foliar optics: trees and shrubs that
//! **grow** toward the light, compete for crown space, thicken by Leonardo's
//! rule, arrange leaves at the golden angle, and change colour with the
//! seasons from measured pigment absorption spectra.
//!
//! - **Space colonisation** ([`colonisation`]): Runions, Lane & Prusinkiewicz
//!   (2007) buds competing for crown attraction points with directional
//!   phototropism toward the supplied sun vector.
//! - **Light competition** ([`light`]): Palubicki et al. (2009) shadow-voxel
//!   grid so crowded trees shade each other's lower branches and grow taller
//!   and narrower than open-field trees.
//! - **Pipe model** ([`pipe_model`]): Leonardo da Vinci's rule
//!   `r_parent^n = Σ r_child^n` (`n = 2` conserves cross-sectional area
//!   exactly across every fork).
//! - **Phyllotaxis** ([`phyllotaxis`]): golden-angle spiral leaf arrangement
//!   `360° · (1 − 1/φ) ≈ 137.508°` along shoots.
//! - **Leaf optics** ([`leaf_optics`]): simplified PROSPECT N-plate reflectance
//!   and transmittance model (Jacquemoud & Baret 1990) driven by cited
//!   chlorophyll *a*, chlorophyll *b*, β-carotene and anthocyanin spectra from
//!   `simbiguity-colour`.
//! - **Species** ([`species`]): oak, birch, maple, pine, apple and hedge
//!   shrub parameter sets.
//!
//! Pure `#![no_std]` with `alloc`, zero external dependencies, deterministic
//! across native and WebAssembly builds.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

mod canopy;
pub mod colonisation;
pub mod error;
pub mod leaf_optics;
pub mod light;
pub mod phyllotaxis;
pub mod pipe_model;
pub mod species;
mod types;

pub use colonisation::{BranchSegment, Leaf, Plant, PlantInput, PlantSnapshot, PlantState};
pub use error::PlantError;
pub use leaf_optics::{
    model_leaf_optics, seasonal_pigments, LeafOptics, LeafPigments, SeasonState,
};
pub use light::{NeighbourCanopy, ShadowGrid};
pub use phyllotaxis::{
    arrange_shoot_leaves, golden_angle_deg, golden_angle_rad, golden_ratio, LeafPlacement,
};
pub use pipe_model::{area_conservation_residual, compute_tree_radii, parent_radius};
pub use species::{CrownEnvelope, Species, SpeciesKind};

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use simbiguity_core::{Seconds, Simulation, Snapshot};
    use simbiguity_math::Vec3;

    /// Acceptance test (`pipe_model_area_conserved_at_forks`):
    /// For `n = 2`, parent cross-sectional area equals the sum of child areas
    /// at every fork (`|r_parent^2 - sum r_child^2| <= 1e-9`).
    #[test]
    fn pipe_model_area_conserved_at_forks() {
        let r = parent_radius(&[0.03, 0.04], 2.0, 0.01);
        assert!((r - 0.05).abs() <= 1e-12, "3-4-5 pipe fork got {r}");
        assert!((area_conservation_residual(r, &[0.03, 0.04]) - 0.0).abs() <= 1e-9);
        let radii = compute_tree_radii(&[None, Some(0), Some(0)], 2.0, 0.01);
        assert_eq!(radii.len(), 3);
        assert!((area_conservation_residual(radii[0], &radii[1..]) - 0.0).abs() <= 1e-9);

        let mut oak = Plant::new(Species::oak(), 42).expect("valid oak");
        oak.grow_years(25, Vec3::Y, &[]).expect("grow 25 years");
        let residual = oak.max_pipe_area_residual();
        assert!(
            (residual - 0.0).abs() <= 1e-9,
            "pipe area conservation residual {residual} exceeded 0 ± 1e-9"
        );
        assert!(oak.trunk_radius() > oak.species().tip_radius_m);
        assert!(oak.crown_width() > 0.0);
    }

    /// Acceptance test (`phyllotaxis_golden_angle`):
    /// Golden divergence angle matches `360° * (1 - 1/phi) = 137.508° ± 0.001°`
    /// and successive leaves placed along a shoot advance by that exact azimuth.
    #[test]
    fn phyllotaxis_golden_angle() {
        assert!((golden_ratio() - 1.618_033_988_749_895).abs() <= 1e-12);
        let deg = golden_angle_deg();
        let rad = golden_angle_rad();
        assert!((rad.to_degrees() - 137.508).abs() <= 0.001);
        assert!(
            (deg - 137.508).abs() <= 0.001,
            "golden angle got {deg}, expected 137.508 ± 0.001"
        );
        let leaves = arrange_shoot_leaves(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            0.01,
            8,
            0.0,
            0.08,
            0.9,
        );
        assert_eq!(leaves.len(), 8);
        for w in leaves.windows(2) {
            let d0 = Vec3::new(w[0].position.x, 0.0, w[0].position.z)
                .normalize()
                .expect("radial dir 0");
            let d1 = Vec3::new(w[1].position.x, 0.0, w[1].position.z)
                .normalize()
                .expect("radial dir 1");
            let step_deg = d0.dot(d1).clamp(-1.0, 1.0).acos().to_degrees();
            assert!(
                (step_deg - deg).abs() <= 0.001,
                "successive leaf angle {step_deg} != {deg}"
            );
        }
    }

    /// Acceptance test (`shoots_lean_toward_light`):
    /// Under one-sided illumination the mean branch direction tilts positively
    /// toward the light relative to overhead illumination.
    #[test]
    fn shoots_lean_toward_light() {
        let side_light = Vec3::new(0.85, 0.52, 0.0).normalize().expect("unit");
        let mut tilted = Plant::new(Species::birch(), 17).expect("valid birch");
        tilted
            .grow_years(18, side_light, &[])
            .expect("grow side-lit");

        let mut overhead = Plant::new(Species::birch(), 17).expect("valid birch");
        overhead
            .grow_years(18, Vec3::Y, &[])
            .expect("grow overhead");

        let horiz_light = Vec3::new(1.0, 0.0, 0.0);
        let side_dot = tilted.mean_branch_direction().dot(horiz_light);
        let overhead_dot = overhead.mean_branch_direction().dot(horiz_light);
        assert!(
            side_dot > overhead_dot + 0.05,
            "side-lit dot {side_dot} did not lean toward light vs overhead {overhead_dot}"
        );
    }

    /// Acceptance test (`crowded_trees_grow_taller_and_narrower`):
    /// The same oak seed surrounded by four neighbours develops a significantly
    /// higher height-to-crown-width ratio than one grown alone in an open field.
    #[test]
    fn crowded_trees_grow_taller_and_narrower() {
        let light = Vec3::new(0.25, 0.94, 0.22).normalize().expect("unit");
        let mut open = Plant::new(Species::oak(), 42).expect("valid oak");
        open.grow_years(40, light, &[]).expect("grow open");

        let neighbours = [
            NeighbourCanopy::new(Vec3::new(3.5, 0.0, 0.3), 12.0, 4.0),
            NeighbourCanopy::new(Vec3::new(-3.5, 0.0, -0.4), 12.0, 4.0),
            NeighbourCanopy::new(Vec3::new(0.3, 0.0, 3.5), 12.0, 4.0),
            NeighbourCanopy::new(Vec3::new(-0.3, 0.0, -3.5), 12.0, 4.0),
        ];
        let mut crowded = Plant::new(Species::oak(), 42).expect("valid oak");
        crowded
            .grow_years(40, light, &neighbours)
            .expect("grow crowded");

        let ratio = crowded.aspect_ratio() / open.aspect_ratio();
        assert!(
            ratio > 1.0,
            "crowded/open aspect ratio {ratio} must exceed 1.0 (crowded {}, open {})",
            crowded.aspect_ratio(),
            open.aspect_ratio()
        );
        assert!(crowded.height() > open.height());
    }

    /// Acceptance test (`summer_leaf_reflectance_peaks_in_green`):
    /// Modelled summer leaf visible reflectance peaks within `550 nm ± 20 nm`.
    #[test]
    fn summer_leaf_reflectance_peaks_in_green() {
        let oak = Species::oak();
        let summer = seasonal_pigments(&oak, 185.0, 22.0).expect("summer pigments");
        let optics = model_leaf_optics(&summer.pigments);
        assert!(
            (optics.peak_visible_nm - 550.0).abs() <= 20.0,
            "summer visible peak {} nm outside 550 ± 20 nm",
            optics.peak_visible_nm
        );
        assert!(
            optics.reflectance_rgb[1] > optics.reflectance_rgb[0]
                && optics.reflectance_rgb[1] > optics.reflectance_rgb[2],
            "summer leaf reflectance {:?} should be green-dominant",
            optics.reflectance_rgb
        );
    }

    /// Acceptance test (`plant_growth_deterministic`):
    /// Two plants with identical species, seed, light, and neighbours produce
    /// bit-identical branches and leaves.
    #[test]
    fn plant_growth_deterministic() {
        let light = Vec3::new(0.3, 0.9, 0.3).normalize().expect("unit");
        let nb = [NeighbourCanopy::new(Vec3::new(3.0, 0.0, 0.0), 10.0, 3.5)];
        let mut a = Plant::new(Species::maple(), 12345).expect("a");
        let mut b = Plant::new(Species::maple(), 12345).expect("b");
        a.grow_years(20, light, &nb).expect("grow a");
        b.grow_years(20, light, &nb).expect("grow b");
        assert_eq!(a.branches(), b.branches());
        assert_eq!(a.leaves(), b.leaves());
    }

    /// Seasonal phenology shifts a birch from green in summer to golden-yellow
    /// in October and bare in winter, and a cool-autumn maple to crimson red.
    #[test]
    fn seasonal_leaf_colour_progression_and_abscission() {
        let birch = Species::birch();
        let autumn_birch = seasonal_pigments(&birch, 288.0, 9.0).expect("autumn birch");
        let birch_opt = model_leaf_optics(&autumn_birch.pigments);
        assert!(
            birch_opt.reflectance_rgb[0] > birch_opt.reflectance_rgb[2]
                && birch_opt.reflectance_rgb[1] > birch_opt.reflectance_rgb[2],
            "autumn birch should be warm golden yellow: {:?}",
            birch_opt.reflectance_rgb
        );

        let winter_birch = seasonal_pigments(&birch, 350.0, 1.0).expect("winter birch");
        assert!(winter_birch.leaf_fraction < 0.05);

        let maple = Species::maple();
        let autumn_maple = seasonal_pigments(&maple, 288.0, 6.0).expect("autumn maple");
        assert!(autumn_maple.pigments.anthocyanin > 10.0);
        let maple_opt = model_leaf_optics(&autumn_maple.pigments);
        assert!(
            maple_opt.reflectance_rgb[0] > maple_opt.reflectance_rgb[1] * 1.2,
            "cool autumn maple should be crimson red: {:?}",
            maple_opt.reflectance_rgb
        );
        assert!(maple_opt.transmission_diffuse > 0.25);

        // Evergreen pine retains foliage in winter.
        let pine = Species::pine();
        let winter_pine = seasonal_pigments(&pine, 355.0, -4.0).expect("winter pine");
        assert!(winter_pine.leaf_fraction > 0.8);

        // Preset pigment profiles produce distinct green, yellow, and crimson optics.
        let sb = model_leaf_optics(&LeafPigments::summer_broadleaf());
        let ay = model_leaf_optics(&LeafPigments::autumn_yellow());
        let ar = model_leaf_optics(&LeafPigments::autumn_red());
        assert!(sb.reflectance_rgb[1] > sb.reflectance_rgb[0]);
        assert!(ay.reflectance_rgb[0] > ay.reflectance_rgb[2]);
        assert!(ar.reflectance_rgb[0] > ar.reflectance_rgb[1]);
    }

    /// `Simulation` and `Snapshot` traits drive deterministic stepping and exact restore.
    #[test]
    fn simulation_and_snapshot_round_trip() {
        let mut plant = Plant::new(Species::apple(), 7).expect("apple");
        plant.apply(PlantInput::SetLightDirection(Vec3::new(0.2, 0.95, 0.1)));
        plant.apply(PlantInput::SetNeighbours(vec![]));
        plant.apply(PlantInput::GrowYears(5));
        assert_eq!(plant.state().age_years, 5);
        assert!(plant.leaf_optics().peak_visible_nm > 400.0);
        assert!(plant.season_state().leaf_fraction > 0.0);
        assert!(plant.crown_width() >= 0.0);

        let snap = plant.snapshot();
        plant.step(Seconds(2.0));
        assert_eq!(plant.age_years(), 7);
        assert!(plant.height() > 0.5);

        plant.restore(&snap);
        assert_eq!(plant.age_years(), 5);
        let snap2 = plant.snapshot();
        assert_eq!(snap, snap2);
    }

    /// Invalid parameters, light vectors, days of year, and temperatures return `PlantError`.
    #[test]
    fn plant_validation_rejects_invalid_inputs() {
        let mut bad = Species::oak();
        bad.pipe_exponent = 0.5;
        assert!(Plant::new(bad, 1).is_err());

        let mut ok = Plant::new(Species::hedge(), 1).expect("hedge");
        assert_eq!(
            ok.grow_year(Vec3::ZERO, &[]),
            Err(PlantError::InvalidLightDirection)
        );
        assert!(ok.set_season(0.0, 15.0).is_err());
        assert!(ok.set_season(400.0, 15.0).is_err());
        assert!(ok.set_season(180.0, f64::NAN).is_err());
        assert_eq!(SpeciesKind::ALL.len(), 6);
        assert_eq!(SpeciesKind::from_slug("oak"), Some(SpeciesKind::Oak));
        assert_eq!(SpeciesKind::from_slug("unknown"), None);
        for kind in SpeciesKind::ALL {
            assert!(kind.species().validate().is_ok());
        }
    }

    /// Shadow grid exposure drops underneath deposited canopies and recovers in open sky.
    #[test]
    fn shadow_grid_shades_below_canopy() {
        let mut grid = ShadowGrid::new(Vec3::new(-6.0, 0.0, -6.0), 1.0, 12, 12, 12);
        let open_exp = grid.exposure_at(Vec3::new(0.0, 2.0, 0.0));
        assert!((open_exp - 1.0).abs() <= 1e-12);
        grid.deposit_point(Vec3::new(1.0, 5.0, 0.0), 0.5, Vec3::Y);
        let nb = NeighbourCanopy::new(Vec3::new(0.0, 0.0, 0.0), 8.0, 3.0);
        grid.deposit_neighbour(&nb, Vec3::Y);
        let shaded_exp = grid.exposure_at(Vec3::new(0.0, 2.0, 0.0));
        assert!(
            shaded_exp < open_exp,
            "shaded {shaded_exp} should be less than open {open_exp}"
        );
        let grad = grid.light_gradient_at(Vec3::new(0.0, 2.0, 0.0));
        assert!(grad.is_finite());
    }
}
