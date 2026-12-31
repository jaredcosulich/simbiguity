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
//!
//! # Quickstart
//!
//! See `examples/plants_quickstart.rs` for the full pipe-model, golden-angle,
//! cantilever-sway, and stepped `Plant` example
//! (`cargo run -p simbiguity-plants --example plants_quickstart`).
//!
//! ```
//! use simbiguity_plants::{cantilever_first_mode_hz, golden_angle_deg, parent_radius};
//!
//! let r_parent = parent_radius(&[0.03, 0.04], 2.0, 0.01);
//! let angle_deg = golden_angle_deg();
//! let f1_hz = cantilever_first_mode_hz(2.0, 0.02, 12.0e9, 700.0);
//! assert!((r_parent - 0.05).abs() <= 1e-12);
//! assert!((angle_deg - 137.508).abs() <= 0.001);
//! assert!((f1_hz - 5.79).abs() / 5.79 <= 0.01);
//! ```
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
mod canopy_outputs;
pub mod colonisation;
pub mod error;
pub mod fall;
pub mod forest;
pub mod grass;
pub mod leaf_optics;
pub mod light;
pub mod oscillator;
pub mod phyllotaxis;
pub mod pipe_model;
pub mod rings;
mod root_traits;
pub mod roots;
pub mod species;
pub mod sway;
mod types;

pub use colonisation::{BranchSegment, Leaf, Plant, PlantInput, PlantSnapshot, PlantState};
pub use error::PlantError;
pub use fall::{
    ballistic_dispersal_distance, samara_descent_speed, terminal_velocity_broadside, FallField,
    FallInput, FallSnapshot, FallState, FallingPlate, FallingRegime, Samara,
    APW_FLUTTER_TUMBLE_I_STAR, GRAVITY_M_S2, MAPLE_SAMARA_CONING_RAD,
};
pub use forest::{
    beer_lambert_light, self_thinning_slope, FallenTree, Forest, ForestInput, ForestSnapshot,
    ForestState, ForestTraits, ForestTree, ForestYearRecord, DEFAULT_EXTINCTION_K,
    DEFAULT_SUCCESSION_POOL, FOREST_INSTANCE_STRIDE,
};
pub use grass::{GrassBlade, GrassConfig, GrassField, WindField};
pub use leaf_optics::{
    model_leaf_optics, seasonal_pigments, LeafOptics, LeafPigments, SeasonState,
};
pub use light::{NeighbourCanopy, ShadowGrid};
pub use phyllotaxis::{
    arrange_shoot_leaves, golden_angle_deg, golden_angle_rad, golden_ratio, LeafPlacement,
};
pub use pipe_model::{area_conservation_residual, compute_tree_radii, parent_radius};
pub use rings::{
    cross_date, latewood_fraction, latewood_fractions, pearson_correlation, ring_widths,
    standardise, RingClimate,
};
pub use roots::{
    feddes_alpha, RootInput, RootSnapshot, RootState, RootSystem, SoilGrid, SoilRetention,
    MAX_ROOT_SEGMENTS, PERMANENT_WILTING_MPA,
};
pub use species::{CrownEnvelope, RootTraits, Species, SpeciesKind};
pub use sway::{
    cantilever_first_mode_hz, euler_bernoulli_drag_deflection_m, BranchModes, BranchTransform,
    ModalOscillator, WoodProperties, AIR_DENSITY_KG_M3, BRANCH_DRAG_COEFF, CANTILEVER_BETA1_L,
    LEAF_DRAG_COEFF,
};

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
        assert!(
            crowded.height() > open.height(),
            "crowded height {} must exceed open height {}",
            crowded.height(),
            open.height()
        );
        assert!(
            crowded.crown_width() < open.crown_width(),
            "crowded crown width {} must be narrower than open crown width {}",
            crowded.crown_width(),
            open.crown_width()
        );
    }

    /// Verifies that neighbours affect growth exclusively through `ShadowGrid`
    /// light occlusion: nearby neighbours with `density == 0.0` produce
    /// bit-identical branches and leaves to growing in an empty open field.
    #[test]
    fn transparent_neighbours_have_zero_effect() {
        let light = Vec3::new(0.25, 0.94, 0.22).normalize().expect("unit");
        let mut open = Plant::new(Species::oak(), 42).expect("valid oak");
        open.grow_years(25, light, &[]).expect("grow open");

        let mut ghosts = [
            NeighbourCanopy::new(Vec3::new(3.5, 0.0, 0.3), 12.0, 4.0),
            NeighbourCanopy::new(Vec3::new(-3.5, 0.0, -0.4), 12.0, 4.0),
            NeighbourCanopy::new(Vec3::new(0.3, 0.0, 3.5), 12.0, 4.0),
            NeighbourCanopy::new(Vec3::new(-0.3, 0.0, -3.5), 12.0, 4.0),
        ];
        for nb in &mut ghosts {
            nb.density = 0.0;
        }
        let mut with_ghosts = Plant::new(Species::oak(), 42).expect("valid oak");
        with_ghosts
            .grow_years(25, light, &ghosts)
            .expect("grow with transparent neighbours");

        assert_eq!(with_ghosts.branches(), open.branches());
        assert_eq!(with_ghosts.leaves(), open.leaves());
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
        assert_eq!(SpeciesKind::ALL.len(), 7);
        assert_eq!(SpeciesKind::from_slug("oak"), Some(SpeciesKind::Oak));
        assert_eq!(SpeciesKind::from_slug("beech"), Some(SpeciesKind::Beech));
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

    /// Acceptance test (`cantilever_first_mode_frequency`):
    /// Circular oak rod (`L = 2 m`, `r = 2 cm`, `E = 12 GPa`, `ρ = 700 kg/m³`)
    /// has first cantilever natural frequency `5.79 Hz ± 1%`.
    #[test]
    fn cantilever_first_mode_frequency() {
        let f = cantilever_first_mode_hz(2.0, 0.02, 12.0e9, 700.0);
        let rel_err = (f - 5.79).abs() / 5.79;
        assert!(
            rel_err <= 0.01,
            "cantilever f1 = {f:.4} Hz outside 5.79 Hz ± 1% (rel_err = {rel_err:.4})"
        );
        // Same value through BranchModes::from_segments for a bare 2 m rod.
        let rod = BranchSegment {
            id: 0,
            start: Vec3::ZERO,
            end: Vec3::new(0.0, 2.0, 0.0),
            radius_start: 0.02,
            radius: 0.02,
            order: 0,
            parent: None,
            age_grown: 1,
            exposure: 1.0,
        };
        let wood = WoodProperties::new(12.0e9, 700.0, 0.0).expect("oak wood");
        let modes = BranchModes::from_segments(&[rod], &[], wood).expect("modes");
        assert!((modes.trunk_frequency_hz() - f).abs() <= 1e-12);
        assert_eq!(cantilever_first_mode_hz(0.0, 0.02, 12.0e9, 700.0), 0.0);
    }

    /// Acceptance test (`exact_oscillator_update_conserves_energy_undamped`):
    /// Undamped `ModalOscillator` stepped 10 000 times conserves mechanical
    /// energy with relative drift `<= 1e-12`.
    #[test]
    fn exact_oscillator_update_conserves_energy_undamped() {
        let mut osc = ModalOscillator::new(5.79, 0.0);
        osc.x = 0.05;
        osc.v = 0.35;
        let e0 = osc.energy();
        assert!(e0 > 0.0);
        for _ in 0..10_000 {
            osc.step(1.0 / 60.0, 0.0);
        }
        let e1 = osc.energy();
        let rel_drift = (e1 - e0).abs() / e0;
        assert!(
            rel_drift <= 1e-12,
            "undamped oscillator energy drift {rel_drift:.3e} exceeded 1e-12 (e0={e0}, e1={e1})"
        );
    }

    /// Acceptance test (`static_deflection_matches_drag_load`):
    /// Under steady cross-flow wind, a damped bare circular cantilever settles
    /// within `<= 2%` of the analytical Euler–Bernoulli static tip deflection.
    #[test]
    fn static_deflection_matches_drag_load() {
        let length = 2.0;
        let radius = 0.02;
        let youngs = 12.0e9;
        let wind_speed = 10.0;
        let rod = BranchSegment {
            id: 0,
            start: Vec3::ZERO,
            end: Vec3::new(0.0, length, 0.0),
            radius_start: radius,
            radius,
            order: 0,
            parent: None,
            age_grown: 1,
            exposure: 1.0,
        };
        let wood = WoodProperties::new(youngs, 700.0, 0.45).expect("wood");
        let mut modes = BranchModes::from_segments(&[rod], &[], wood).expect("modes");
        for _ in 0..400 {
            modes.step(0.02, |_| Vec3::new(wind_speed, 0.0, 0.0));
        }
        let simulated = modes.tip_deflection(0).x;
        let analytical = euler_bernoulli_drag_deflection_m(length, radius, youngs, wind_speed);
        let rel_err = (simulated - analytical).abs() / analytical;
        assert!(
            rel_err <= 0.02,
            "static deflection {simulated:.6} m differed from Euler-Bernoulli {analytical:.6} m by {:.2}% (> 2%)",
            rel_err * 100.0
        );
    }

    /// Acceptance test (`gust_travels_at_wind_speed`):
    /// Travelling gust waves in `GrassField` propagate across the meadow at
    /// `5.0 m/s ± 5%` when driven by a `5.0 m/s` `WindField`.
    #[test]
    fn gust_travels_at_wind_speed() {
        let wind_speed = 5.0;
        let mut wind = WindField::new(42);
        wind.set_wind(simbiguity_math::Vec2::new(wind_speed, 0.0), 0.0);
        wind.set_turbulence(0.6, 12.0);

        let cfg = GrassConfig {
            cols: 64,
            rows: 4,
            origin_xz: simbiguity_math::Vec2::new(-16.0, -2.0),
            span_xz: simbiguity_math::Vec2::new(32.0, 4.0),
            blade_frequency_hz: 2.5,
            damping_ratio: 0.35,
            drag_sensitivity: 0.015,
        };
        let mut field = GrassField::new(cfg).expect("grass field");

        let dt = 0.01;
        // Warm up past initial start-up transient.
        for _ in 0..200 {
            wind.step(dt);
            field.step(dt, &wind);
        }

        let c_up = 16usize;
        let c_down = 24usize;
        let dx = field.tile_center(c_down, 2).x - field.tile_center(c_up, 2).x;
        assert!((dx - 4.0).abs() <= 1e-9);

        let n = 500usize;
        let mut up = alloc::vec::Vec::with_capacity(n);
        let mut down = alloc::vec::Vec::with_capacity(n);
        for _ in 0..n {
            wind.step(dt);
            field.step(dt, &wind);
            up.push(field.bend_at_tile(c_up, 2).x);
            down.push(field.bend_at_tile(c_down, 2).x);
        }

        let mean_up = up.iter().sum::<f64>() / n as f64;
        let mean_down = down.iter().sum::<f64>() / n as f64;
        let mut best_lag = 1usize;
        let mut best_corr = f64::NEG_INFINITY;
        for lag in 10..=150 {
            let count = n - lag;
            let mut sum = 0.0;
            for t in 0..count {
                sum += (up[t] - mean_up) * (down[t + lag] - mean_down);
            }
            let corr = sum / count as f64;
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        let measured_speed = dx / (best_lag as f64 * dt);
        let rel_err = (measured_speed - wind_speed).abs() / wind_speed;
        assert!(
            rel_err <= 0.05,
            "measured gust wave speed {measured_speed:.3} m/s outside 5.0 m/s ± 5% (lag={best_lag}, rel_err={rel_err:.4})"
        );
    }

    /// Exercises `WoodProperties` catalog loading/validation, all `ModalOscillator`
    /// damping regimes, hierarchical `BranchModes` frequency/storm scaling, and
    /// `WindField` / `GrassField` edge cases.
    #[test]
    fn sway_and_grass_unit_invariants() {
        let oak = WoodProperties::from_catalog("oak").expect("oak catalog");
        let pine = WoodProperties::from_catalog("pine").expect("pine catalog");
        assert!(oak.youngs_modulus_pa > pine.youngs_modulus_pa);
        assert!(WoodProperties::from_catalog("nonexistent").is_err());
        assert!(WoodProperties::new(-1.0, 700.0, 0.1).is_err());
        assert!(WoodProperties::new(1e10, 0.0, 0.1).is_err());
        assert!(WoodProperties::new(1e10, 700.0, -0.1).is_err());
        for kind in SpeciesKind::ALL {
            assert!(WoodProperties::for_species(kind).youngs_modulus_pa > 0.0);
        }

        // Underdamped, critically damped, and overdamped oscillators converge to equilibrium.
        let mut custom_osc = ModalOscillator::from_omega(core::f64::consts::TAU * 2.0, 0.3);
        custom_osc.step(0.05, custom_osc.omega * custom_osc.omega * 0.25);
        assert!(custom_osc.x > 0.0);
        for z in [0.25, 1.0, 1.6] {
            let mut osc = ModalOscillator::new(3.0, z);
            let accel = osc.omega * osc.omega * 0.5;
            for _ in 0..200 {
                osc.step(0.05, accel);
            }
            assert!((osc.x - 0.5).abs() < 1e-3, "z={z} settled at {}", osc.x);
            osc.reset();
            assert_eq!(osc.x, 0.0);
            assert_eq!(osc.v, 0.0);
        }

        // Mature oak vs juvenile sapling in storm wind + still-air rest guarantee.
        let mut oak_tree = Plant::new(Species::oak(), 42).expect("oak");
        oak_tree.grow_years(40, Vec3::Y, &[]).expect("grow oak");
        let mut oak_modes =
            BranchModes::from_plant(&oak_tree, WoodProperties::for_species(SpeciesKind::Oak))
                .expect("oak modes");
        assert!(oak_modes.frequency_hz(0) > 0.0);
        assert!(oak_modes.twig_frequency_hz() > oak_modes.trunk_frequency_hz());
        assert_eq!(oak_modes.max_bend_deg(), 0.0);
        assert_eq!(oak_modes.trunk_bend_deg(), 0.0);

        // Still air produces strictly zero wind, zero bend, and exact 128 RGBA8 packing.
        let mut wf = WindField::new(9);
        assert_eq!(wf.wind_at(Vec3::new(3.0, 2.0, -1.0)), Vec3::ZERO);
        assert_eq!(wf.gust_envelope_at(Vec3::ZERO), 0.0);
        let mut gf = GrassField::new(GrassConfig::default()).expect("gf");
        gf.step(0.05, &wf);
        assert_eq!(gf.mean_bend(), 0.0);
        let mut packed = alloc::vec::Vec::new();
        gf.pack_bend_rgba8(&mut packed);
        assert!(packed
            .iter()
            .all(|&w| (w & 0xff) == 128 && ((w >> 8) & 0xff) == 128));

        // Invalid GrassConfig parameters are rejected.
        let bad_cfg = GrassConfig {
            cols: 1,
            ..GrassConfig::default()
        };
        assert!(GrassField::new(bad_cfg).is_err());

        // Blade placement respects trunk exclusions and is deterministic.
        let excl = [(simbiguity_math::Vec2::ZERO, 1.5)];
        let blades = gf.generate_blades(2, 42, [0.2, 0.5, 0.1], &excl);
        assert!(!blades.is_empty());
        assert!(blades
            .iter()
            .all(|b| b.position.x * b.position.x + b.position.z * b.position.z >= 1.5 * 1.5));

        // Wind bends branches and grass tiles and resets cleanly.
        wf.set_wind(simbiguity_math::Vec2::new(15.0, 0.0), 3.0);
        assert_eq!(wf.mean_wind(), simbiguity_math::Vec2::new(15.0, 0.0));
        gf.step_with(0.1, |_| Vec3::new(12.0, 0.0, 0.0));
        assert!(gf.sample_bend(0.0, 0.0).x > 0.0);
        for _ in 0..30 {
            wf.step(0.05);
            oak_modes.step(0.05, |p| wf.wind_at(p));
        }
        assert!(oak_modes.max_bend_deg() > 0.1);
        assert!(oak_modes.elapsed_s() > 1.0);
        if let Some(leaf) = oak_tree.leaves().first() {
            let (p, _) = oak_modes.deformed_leaf_transform(leaf, 1.5);
            assert!(p.is_finite());
        }
        oak_modes.reset();
        assert_eq!(oak_modes.max_bend_deg(), 0.0);
    }

    /// Acceptance test (`taproot_length_grows_linearly`):
    /// At `1 cm/day` for `30 days` in uniform wet soil with no obstacles,
    /// the primary taproot elongates to `0.30 m ± 1e-9`.
    #[test]
    fn taproot_length_grows_linearly() {
        let soil = SoilGrid::uniform_wet(Vec3::new(-1.0, -1.5, -1.0), 0.1, 20, 15, 20, 0.36)
            .expect("uniform wet soil");
        let mut roots = RootSystem::new(Species::oak(), 42).expect("oak roots");
        roots.grow(30.0, &soil).expect("grow 30 days");
        let len = roots.taproot_length();
        assert!(
            (len - 0.30).abs() <= 1e-9,
            "taproot length {len:.12} m outside 0.30 ± 1e-9 m"
        );
        assert!(roots.max_depth() >= 0.299_999_999);
        assert!(roots.total_length() >= len);
    }

    /// Acceptance test (`roots_turn_toward_wet_soil`):
    /// With one side of the soil grid wetter than the other, growing roots
    /// steer toward the moisture gradient so the root-length centroid shifts
    /// strictly toward the wet side (`> 0`).
    #[test]
    fn roots_turn_toward_wet_soil() {
        let (nx, ny, nz) = (24, 16, 1);
        let cell = 0.08;
        let origin = Vec3::new(-0.96, -1.28, -0.04);
        let mut theta = vec![0.18; nx * ny * nz];
        for iy in 0..ny {
            for ix in 0..nx {
                let frac = ix as f64 / (nx - 1) as f64;
                theta[iy * nx + ix] = 0.16 + 0.22 * frac;
            }
        }
        let soil =
            SoilGrid::from_water_content(origin, cell, nx, ny, nz, &theta, SoilRetention::loam())
                .expect("gradient soil");
        let mut roots = RootSystem::new(Species::oak(), 77).expect("oak roots");
        roots.grow(50.0, &soil).expect("grow in wet-right gradient");
        let shift_x = roots.root_centroid().x - roots.origin().x;
        assert!(
            shift_x > 0.0,
            "root centroid shift {shift_x:.5} m must be > 0 toward wet +x side"
        );
    }

    /// Acceptance test (`uptake_meets_demand_in_wet_soil`):
    /// In uniformly wet soil above the stress onset potential, total extracted
    /// root water uptake matches transpiration demand within `<= 1e-9` relative.
    #[test]
    fn uptake_meets_demand_in_wet_soil() {
        let soil = SoilGrid::uniform_wet(Vec3::new(-1.0, -1.5, -1.0), 0.1, 20, 15, 20, 0.36)
            .expect("wet soil");
        let mut roots = RootSystem::new(Species::birch(), 19).expect("birch roots");
        roots.grow(40.0, &soil).expect("grow birch roots");
        let demand = 0.0025;
        let sink = roots.uptake(&soil, demand);
        assert_eq!(sink.len(), soil.len());
        let actual: f64 = sink.iter().sum();
        let rel_err = (actual - demand).abs() / demand;
        assert!(
            rel_err <= 1e-9,
            "wet-soil uptake {actual:.12} differed from demand {demand:.12} by rel_err {rel_err:.3e}"
        );
        // Zero-allocation `uptake_into` produces the exact same sum.
        let mut scratch = vec![0.0; soil.len()];
        let taken_into = roots.uptake_into(&soil, demand, &mut scratch);
        assert!((taken_into - actual).abs() <= 1e-15);
        assert_eq!(scratch, sink);
    }

    /// Acceptance test (`no_uptake_below_wilting_point`):
    /// At or drier than the permanent wilting point (`-1.5 MPa`), Feddes root
    /// water uptake is strictly `0.0` in every cell.
    #[test]
    fn no_uptake_below_wilting_point() {
        let wet = SoilGrid::uniform_wet(Vec3::new(-1.0, -1.5, -1.0), 0.1, 20, 15, 20, 0.35)
            .expect("wet soil");
        let mut roots = RootSystem::new(Species::maple(), 31).expect("maple roots");
        roots.grow(35.0, &wet).expect("grow roots");

        for psi in [PERMANENT_WILTING_MPA, -2.0, -3.5] {
            let dry =
                SoilGrid::uniform_potential(Vec3::new(-1.0, -1.5, -1.0), 0.1, 20, 15, 20, psi)
                    .expect("dry soil");
            let sink = roots.uptake(&dry, 0.004);
            let total: f64 = sink.iter().sum();
            assert_eq!(total, 0.0, "uptake at {psi} MPa must be strictly 0.0");
            assert!(sink.iter().all(|&v| v == 0.0));
        }
    }

    /// Acceptance test (`roots_deterministic`):
    /// Two root systems constructed with the same species and seed in identical
    /// soil produce bit-identical segments and water uptake sinks.
    #[test]
    fn roots_deterministic() {
        let (nx, ny, nz) = (16, 12, 16);
        let origin = Vec3::new(-0.8, -1.2, -0.8);
        let mut theta = vec![0.24; nx * ny * nz];
        for iz in 0..nz {
            for iy in 0..ny {
                for ix in 0..nx {
                    let idx = (iz * ny + iy) * nx + ix;
                    theta[idx] = 0.18 + 0.18 * (ix as f64 / (nx - 1) as f64);
                }
            }
        }
        let soil =
            SoilGrid::from_water_content(origin, 0.1, nx, ny, nz, &theta, SoilRetention::loam())
                .expect("soil");
        let mut a = RootSystem::new(Species::pine(), 9001).expect("a");
        let mut b = RootSystem::new(Species::pine(), 9001).expect("b");
        a.grow(45.0, &soil).expect("grow a");
        b.grow(45.0, &soil).expect("grow b");
        assert_eq!(a.segments(), b.segments());
        assert_eq!(a.uptake(&soil, 0.003), b.uptake(&soil, 0.003));
        assert_eq!(a.active_tip_positions(), b.active_tip_positions());
    }

    /// Exercises `SoilRetention`, `feddes_alpha`, `SoilGrid` constructors/mutations,
    /// `RootTraits` validation, point queries, `Simulation` and `Snapshot` round-trips.
    #[test]
    fn roots_simulation_snapshot_point_queries_and_validation() {
        // Retention curves round-trip theta <-> psi and reject invalid params.
        for ret in [
            SoilRetention::loam(),
            SoilRetention::sandy_loam(),
            SoilRetention::clay_loam(),
        ] {
            assert!(ret.validate().is_ok());
            let psi = ret.potential_from_content(0.25);
            let theta = ret.content_from_potential(psi);
            assert!((theta - 0.25).abs() < 1e-9);
            assert_eq!(ret.potential_from_content(1.0), ret.psi_air_entry_mpa);
            assert_eq!(ret.content_from_potential(0.0), ret.theta_saturated);
            assert_eq!(ret.potential_from_content(f64::NAN), -20.0);
            assert_eq!(ret.content_from_potential(f64::NAN), ret.theta_residual);
        }
        let bad_ret = SoilRetention {
            theta_residual: 0.5,
            theta_saturated: 0.4,
            ..SoilRetention::loam()
        };
        assert!(bad_ret.validate().is_err());

        // Feddes reduction curve boundaries.
        assert_eq!(feddes_alpha(-0.02, -0.10, -1.50), 1.0);
        assert_eq!(feddes_alpha(-1.50, -0.10, -1.50), 0.0);
        assert_eq!(feddes_alpha(-2.50, -0.10, -1.50), 0.0);
        assert_eq!(feddes_alpha(f64::NAN, -0.10, -1.50), 0.0);
        let mid_alpha = feddes_alpha(-0.80, -0.10, -1.50);
        assert!((mid_alpha - 0.5).abs() < 1e-12);

        // SoilGrid constructors, mutation, uptake, irrigation, and validation errors.
        let mut grid = SoilGrid::from_water_potential(
            Vec3::new(-0.5, -1.0, -0.5),
            0.25,
            4,
            4,
            4,
            &vec![-0.05; 64],
            SoilRetention::loam(),
        )
        .expect("grid from potential");
        assert_eq!(grid.dimensions(), (4, 4, 4));
        assert_eq!(grid.len(), 64);
        assert!(!grid.is_empty());
        assert!((grid.cell_volume() - 0.015_625).abs() < 1e-12);
        assert_eq!(grid.retention(), SoilRetention::loam());
        assert_eq!(grid.water_content().len(), 64);
        assert_eq!(grid.water_potential_mpa().len(), 64);
        assert_eq!(grid.flat_index(1, 2, 0), 9);
        assert!(grid.cell_index(Vec3::new(0.0, -0.5, 0.0)).is_some());
        assert!(grid.cell_index(Vec3::new(9.0, 0.0, 0.0)).is_none());
        grid.add_water_sphere(Vec3::new(0.0, -0.4, 0.0), 0.35, 0.002);
        let before_theta = grid.water_content_at(Vec3::new(0.0, -0.4, 0.0));
        assert!(before_theta > 0.25);
        assert!(grid.water_potential_at(Vec3::new(0.0, -0.4, 0.0)) < 0.0);
        assert!(grid
            .moisture_gradient_at(Vec3::new(0.0, -0.4, 0.0))
            .is_finite());
        assert!(grid.set_water_content_slice(&[0.3; 3]).is_err());
        assert!(grid.apply_uptake(&[-0.1; 64]).is_err());
        assert!(SoilGrid::uniform_wet(Vec3::ZERO, 0.0, 2, 2, 2, 0.3).is_err());
        assert!(SoilGrid::uniform_potential(Vec3::ZERO, 0.1, 2, 2, 2, 0.2).is_err());

        // RootTraits validation rejects invalid fields.
        let mut bad_sp = Species::apple();
        bad_sp.roots.taproot_elongation_m_per_day = 0.0;
        assert!(RootSystem::new(bad_sp, 1).is_err());
        assert!(RootSystem::new_at(Species::oak(), Vec3::new(f64::NAN, 0.0, 0.0), 1).is_err());

        // Simulation + Snapshot round-trip and point queries.
        let mut sys = RootSystem::new(Species::oak(), 11).expect("sys");
        assert_eq!(sys.seed(), 11);
        assert_eq!(sys.species().kind, SpeciesKind::Oak);
        assert!(sys.grow(-1.0, &grid).is_err());
        sys.apply(RootInput::SetSoil(grid.clone()));
        sys.apply(RootInput::SetDemand(0.00005));
        sys.apply(RootInput::AddWater {
            center: Vec3::new(0.2, -0.3, 0.0),
            radius_m: 0.3,
            volume_m3: 0.001,
        });
        sys.apply(RootInput::GrowDays(15.0));
        assert_eq!(sys.age_days(), 15.0);
        assert!(sys.state().segment_count > 0);
        assert!(sys.root_length_density_at(Vec3::new(0.0, -0.1, 0.0), 0.25) > 0.0);
        assert_eq!(sys.root_length_density_at(Vec3::ZERO, -1.0), 0.0);
        assert!(sys.nearest_root_distance(Vec3::new(0.0, -0.1, 0.0)) < 0.2);
        assert!(sys.mean_root_zone_potential(&grid) < 0.0);
        assert!(sys.wilting_fraction() < 0.05);
        assert!(sys.active_tip_count() >= 1);

        let snap = sys.snapshot();
        sys.record_uptake(0.0005, 0.001);
        assert!((sys.wilting_fraction() - 0.5).abs() < 1e-12);
        sys.step(Seconds(10.0));
        assert_eq!(sys.age_days(), 25.0);
        sys.restore(&snap);
        assert_eq!(sys.age_days(), 15.0);
        assert_eq!(sys.snapshot(), snap);
    }

    /// Acceptance test (`one_ring_per_year`):
    /// Feeding 100 annual climate records produces exactly 100 positive rings.
    #[test]
    fn one_ring_per_year() {
        let climate = vec![RingClimate::new(19.0, 0.7); 100];
        let widths = ring_widths(&Species::oak(), &climate);
        assert_eq!(widths.len(), 100);
        assert!(widths.iter().all(|&w| w.is_finite() && w > 0.0));
    }

    /// Acceptance test (`drought_year_ring_is_narrower`):
    /// At the same tree age, a drought growing season produces a strictly
    /// narrower annual ring than a well-watered season (`drought / normal < 1.0`).
    #[test]
    fn drought_year_ring_is_narrower() {
        let mut normal = vec![RingClimate::new(20.0, 0.72); 50];
        let mut drought = normal.clone();
        drought[25] = RingClimate::new(23.0, 0.14);
        normal[25] = RingClimate::new(20.0, 0.72);

        let w_norm = ring_widths(&Species::oak(), &normal);
        let w_drought = ring_widths(&Species::oak(), &drought);
        let ratio = w_drought[25] / w_norm[25];
        assert!(
            ratio < 1.0,
            "drought / normal ring width ratio {ratio} must be < 1.0"
        );
        assert!(
            ratio < 0.35,
            "severe drought ratio {ratio} should show clear narrowing"
        );
    }

    /// Acceptance test (`age_trend_narrows_rings`):
    /// Under constant climate, year 80 is strictly narrower than year 10
    /// (`year80 / year10 < 1.0`) due to biological age-trend tapering.
    #[test]
    fn age_trend_narrows_rings() {
        let climate = vec![RingClimate::new(20.0, 0.72); 100];
        let widths = ring_widths(&Species::oak(), &climate);
        let ratio = widths[79] / widths[9];
        assert!(
            ratio < 1.0,
            "year 80 / year 10 ring width ratio {ratio} must be < 1.0"
        );
        assert!(widths[0] > widths[9] && widths[9] > widths[79]);
    }

    /// Acceptance test (`trees_cross_date`):
    /// Two different species grown under the same valley climate yield
    /// standardised ring-width indices with Pearson correlation `r > 0.6`.
    #[test]
    fn trees_cross_date() {
        let mut rng = simbiguity_core::Rng::new(42);
        let mut valley = alloc::vec::Vec::with_capacity(100);
        for yr in 0..100 {
            let mut moist = 0.25 + 0.65 * rng.next_f64();
            let temp = 12.0 + 14.0 * rng.next_f64();
            if (40..50).contains(&yr) {
                moist = 0.14 + 0.06 * rng.next_f64();
            }
            valley.push(RingClimate::new(temp, moist));
        }

        let oak_std = standardise(&ring_widths(&Species::oak(), &valley));
        let pine_std = standardise(&ring_widths(&Species::pine(), &valley));
        let r = pearson_correlation(&oak_std, &pine_std);
        assert!(
            r > 0.6,
            "same-valley oak and pine standardised correlation {r} must exceed 0.6"
        );
    }

    /// Acceptance test (`cross_date_finds_offset`):
    /// A shifted floating sample from a different valley species recovers its
    /// exact calendar offset (`0 years` error) when cross-dated against the
    /// master chronology.
    #[test]
    fn cross_date_finds_offset() {
        let mut rng = simbiguity_core::Rng::new(108);
        let mut valley = alloc::vec::Vec::with_capacity(100);
        for yr in 0..100 {
            let mut moist = 0.20 + 0.70 * rng.next_f64();
            let temp = 11.0 + 15.0 * rng.next_f64();
            if (38..48).contains(&yr) {
                moist = 0.13 + 0.05 * rng.next_f64();
            }
            valley.push(RingClimate::new(temp, moist));
        }

        let true_offset: usize = 24;
        let sample_len: usize = 48;
        let master = standardise(&ring_widths(&Species::oak(), &valley));
        let sample = standardise(&ring_widths(
            &Species::pine(),
            &valley[true_offset..true_offset + sample_len],
        ));
        let (recovered, r) = cross_date(&master, &sample);
        assert_eq!(
            recovered - (true_offset as isize),
            0,
            "expected 0-year offset error, got recovered={recovered} vs true={true_offset} (r={r:.3})"
        );
        assert!(r > 0.6, "cross-date correlation {r} should exceed 0.6");
    }
}
