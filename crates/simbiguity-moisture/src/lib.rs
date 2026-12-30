#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-moisture
//!
//! Moisture transport in porous sheets: capillary uptake by sorptivity,
//! nonlinear Richards diffusion, Magnus evaporation to room air, and
//! dissolved solute transport that produces the coffee-ring effect naturally.
//!
//! # Quickstart
//!
//! See `examples/moisture_quickstart.rs` for the full Magnus–Tetens and stepped
//! Hall & Hoff sorptivity `Sheet` example
//! (`cargo run -p simbiguity-moisture --example moisture_quickstart`).
//!
//! ```
//! use simbiguity_moisture::{
//!     saturation_vapour_pressure_kpa, vapour_pressure_deficit_kpa, AmbientAir,
//! };
//!
//! let es_20c = saturation_vapour_pressure_kpa(20.0);
//! let vpd_room = vapour_pressure_deficit_kpa(AmbientAir::ROOM);
//! assert!((es_20c - 2.339).abs() / 2.339 <= 0.005);
//! assert!(vpd_room > 0.0);
//! ```
//!
//! ## Physical model
//!
//! - **Capillary uptake & spreading.** A porous sheet holds volumetric
//!   moisture content `θ` (`0..=θ_sat`, m³ water per m³ bulk). Transport obeys
//!   horizontal Richards diffusion `∂θ/∂t = ∇·(D(θ)∇θ)` with exponential
//!   diffusivity `D(θ) = D₀·exp(B·θ/θ_sat)` calibrated via the exact
//!   Boltzmann constant so free absorption from a saturated edge follows
//!   Hall & Hoff's square-root law `i(t) = S·√t`.
//! - **Non-porous materials.** Glass, metals and glazed porcelain have no
//!   accessible pore space (`θ_sat = 0, S = 0`): drops added with
//!   [`Sheet::wet_at`] bead on the surface (`surface_water`) and absorb
//!   strictly `0.0` into the pores.
//! - **Evaporation.** Driven by the vapour-pressure deficit
//!   `e_s(T)·(1 − RH)` using the Magnus–Tetens saturation formula
//!   ([`saturation_vapour_pressure_kpa`]). Evaporation is enhanced along a
//!   wet/dry perimeter where vapour escapes into dry surrounding air
//!   (Deegan et al., 1997).
//! - **Solute & coffee rings.** Dissolved ink, tea or coffee advects upwind
//!   with capillary flow and precipitates into permanent `stain` where water
//!   evaporates and concentrates the solution, leaving a darker tide-mark
//!   along the drying rim.
//! - **Deterministic implicit stepping.** Every step uses backward Euler on
//!   the Kirchhoff potential with fixed Newton iterations, so large time steps
//!   remain stable and replay bit-identically across platforms.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;
pub mod evaporation;
mod linear;
mod material;
mod sheet;
pub mod solute;
mod solver;
mod step;

pub use error::MoistureError;
pub use evaporation::{
    evaporation_flux_m_per_s, saturation_vapour_pressure_kpa, vapour_pressure_deficit_kpa,
    AmbientAir, DEFAULT_MASS_TRANSFER_COEFF, EDGE_EVAPORATION_BOOST,
};
pub use material::SheetMaterial;
pub use sheet::{MoistureInput, Sheet, SheetState};
pub use solute::JAMMING_CONCENTRATION;
pub use solver::{Boundary, DiffusionStats, BOLTZMANN_K_SQUARED, DIFFUSIVITY_STEEPNESS};

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::{Seconds, Simulation, Snapshot};
    use simbiguity_math::Vec2;

    // -----------------------------------------------------------------------
    // Plan Acceptance Values & capabilities.toml `proves` tests
    // -----------------------------------------------------------------------

    /// Hall & Hoff sorptivity uptake: S = 0.1 mm/√s yields i(100 s) = 1.0 mm (±3%).
    #[test]
    fn sorptivity_uptake_after_100_seconds() {
        // S = 0.1 mm/sqrt(s) = 1e-4 m/sqrt(s); after t = 100 s, i = S*sqrt(t) = 1.0 mm (+/- 3%).
        let mat = SheetMaterial::porous(0.40, 0.1e-3, 0.35, 1.0e-3).unwrap();
        let mut sheet = Sheet::new(200, 1, 0.05e-3, mat)
            .unwrap()
            .with_evaporation(false)
            .with_boundary(Boundary::SaturatedLeft);
        for _ in 0..200 {
            sheet.step_seconds(0.5);
        }
        // Verify exact Kirchhoff round-trip on the calibrated diffusivity model.
        let model = solver::DiffusivityModel::from_sorptivity(0.1e-3, 0.35);
        assert!((model.theta_of_phi(model.phi(0.2)) - 0.2).abs() < 1e-12);
        let expected_m = 1.0e-3;
        let uptake_m = sheet.uptake_depth();
        let rel_err = (uptake_m - expected_m).abs() / expected_m;
        assert!(
            rel_err <= 0.03,
            "uptake after 100 s was {:.5} mm, expected 1.0 mm (rel err {:.3}%)",
            uptake_m * 1e3,
            rel_err * 100.0
        );
    }

    /// Hall & Hoff √t scaling: quadrupling time from 25 s to 100 s doubles uptake (±2%).
    #[test]
    fn uptake_doubles_when_time_quadruples() {
        // Hall & Hoff sqrt(t) law: i(4t) / i(t) = 2.0 (+/- 2%).
        let mat = SheetMaterial::porous(0.40, 0.1e-3, 0.35, 1.0e-3).unwrap();
        let mut sheet = Sheet::new(260, 1, 0.06e-3, mat)
            .unwrap()
            .with_evaporation(false)
            .with_boundary(Boundary::SaturatedLeft);
        for _ in 0..50 {
            sheet.step_seconds(0.5);
        }
        let uptake_25 = sheet.uptake_depth();
        for _ in 0..150 {
            sheet.step_seconds(0.5);
        }
        let uptake_100 = sheet.uptake_depth();
        let ratio = uptake_100 / uptake_25;
        let rel_err = (ratio - 2.0).abs() / 2.0;
        assert!(
            rel_err <= 0.02,
            "uptake(100s)/uptake(25s) was {ratio:.4}, expected 2.0 (+/- 2%)"
        );
    }

    /// Magnus–Tetens saturation vapour pressure at 20 °C matches 2.339 kPa (±0.5%) and rises with T.
    #[test]
    fn magnus_saturation_pressure_20c() {
        // Magnus-Tetens saturation vapour pressure at 20 C is 2.339 kPa (+/- 0.5%).
        let es = saturation_vapour_pressure_kpa(20.0);
        let expected = 2.339;
        let rel_err = (es - expected).abs() / expected;
        assert!(
            rel_err <= 0.005,
            "e_s(20 C) = {es:.5} kPa, expected {expected} kPa (rel err {:.4}%)",
            rel_err * 100.0
        );
        // Strictly increases with temperature and drives positive flat-sheet evaporation flux.
        assert!(saturation_vapour_pressure_kpa(10.0) < es);
        assert!(saturation_vapour_pressure_kpa(30.0) > es);
        assert!(evaporation_flux_m_per_s(AmbientAir::ROOM) > 0.0);
    }

    /// With evaporation disabled, total water volume is conserved within 1e-9 over 1000 steps.
    #[test]
    fn water_mass_conserved_without_evaporation() {
        // Relative water mass change over 1000 steps without evaporation must be <= 1e-9.
        let mat = SheetMaterial::porous(0.68, 0.45e-3, 0.62, 0.4e-3).unwrap();
        let mut sheet = Sheet::new(15, 15, 2.0e-3, mat)
            .unwrap()
            .with_evaporation(false);
        let (pw, ph) = sheet.physical_size();
        sheet.wet_at(Vec2::new(pw * 0.5, ph * 0.5), 1.5e-8).unwrap();
        let initial = sheet.total_water_volume();
        assert!(initial > 0.0);
        for _ in 0..1000 {
            sheet.step_seconds(0.5);
        }
        let final_vol = sheet.total_water_volume();
        let rel_change = (final_vol - initial).abs() / initial;
        assert!(
            rel_change <= 1e-9,
            "water mass drifted by relative {rel_change:.3e} over 1000 steps"
        );
    }

    /// A drying tea spill on cotton leaves a coffee ring with rim/centre stain ≥ 2.0 and conserves solute.
    #[test]
    fn drying_drop_leaves_ring() {
        // A tea spill on a cotton sheet dries to a coffee ring with rim/centre stain >= 2.0.
        let mut sheet = Sheet::from_catalog(37, 37, 1.5e-3, 0.40e-3, "cotton")
            .unwrap()
            .with_air(AmbientAir::new(22.0, 0.40).unwrap())
            .unwrap();
        let (pw, ph) = sheet.physical_size();
        sheet
            .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 1.6e-8, 1.0, 7.5e-3)
            .unwrap();
        let initial_solute = sheet.total_solute();
        for _ in 0..130 {
            sheet.step_seconds(5.0);
        }
        let (w, h) = sheet.dimensions();
        let cx = w / 2;
        let cy = h / 2;
        let center = sheet.stain(cx, cy);
        let mut peak_rim = 0.0f64;
        for r in 2..(w / 2) {
            for &(px, py) in &[(cx + r, cy), (cx - r, cy), (cx, cy + r), (cx, cy - r)] {
                peak_rim = peak_rim.max(sheet.stain(px, py));
            }
        }
        assert!(peak_rim > 0.0, "expected visible deposited stain along rim");
        let ratio = if center > 1e-9 {
            peak_rim / center
        } else {
            f64::INFINITY
        };
        assert!(
            ratio >= 2.0,
            "expected coffee-ring rim/centre ratio >= 2.0, got {ratio:.2} (rim={peak_rim:.4}, centre={center:.4})"
        );
        // Solute mass is conserved across advection and precipitation.
        let rel_solute = (sheet.total_solute() - initial_solute).abs() / initial_solute;
        assert!(
            rel_solute < 1e-6,
            "solute mass drift too high: {rel_solute:.3e}"
        );
    }

    /// Non-porous window glass absorbs strictly 0.0 into pores and holds the entire drop as surface beads.
    #[test]
    fn non_porous_glass_absorbs_nothing() {
        // Window glass has porous: None — strictly 0.0 absorbed into pores; drop beads on surface.
        let mut glass = Sheet::from_catalog(15, 15, 1.5e-3, 0.4e-3, "glass")
            .unwrap()
            .with_evaporation(false);
        assert!(!glass.material().is_porous());
        let (pw, ph) = glass.physical_size();
        let absorbed = glass.wet_at(Vec2::new(pw * 0.5, ph * 0.5), 2.0e-8).unwrap();
        assert_eq!(absorbed, 0.0);
        assert_eq!(glass.absorbed_water_volume(), 0.0);
        assert!((glass.surface_water_volume() - 2.0e-8).abs() < 1e-18);

        for _ in 0..100 {
            glass.step_seconds(1.0);
        }
        assert_eq!(glass.absorbed_water_volume(), 0.0);
        for y in 0..15 {
            for x in 0..15 {
                assert_eq!(glass.moisture_content(x, y), 0.0);
                assert_eq!(glass.wetness(x, y), 0.0);
            }
        }
    }

    /// Warm dry room air dries damp lime plaster far faster than cold humid room air via Magnus VPD.
    #[test]
    fn warm_dry_plaster_dries_faster_than_cold_humid() {
        // Warm dry air (28 C, 25% RH) has much higher VPD than cold humid air (10 C, 80% RH).
        let warm_air = AmbientAir::WARM_DRY
            .with_mass_transfer_coeff(3.5e-8)
            .unwrap();
        let cold_air = AmbientAir::COLD_HUMID
            .with_mass_transfer_coeff(3.5e-8)
            .unwrap();
        assert!(
            vapour_pressure_deficit_kpa(warm_air) > 8.0 * vapour_pressure_deficit_kpa(cold_air)
        );

        let mut warm = Sheet::from_catalog(11, 11, 2.0e-3, 0.45e-3, "lime-plaster")
            .unwrap()
            .with_air(warm_air)
            .unwrap();
        let mut cold = Sheet::from_catalog(11, 11, 2.0e-3, 0.45e-3, "lime-plaster")
            .unwrap()
            .with_air(cold_air)
            .unwrap();
        warm.wet_uniform(0.85).unwrap();
        cold.wet_uniform(0.85).unwrap();

        for _ in 0..60 {
            warm.step_seconds(10.0);
            cold.step_seconds(10.0);
        }
        assert!(
            warm.mean_moisture() < cold.mean_moisture() * 0.5,
            "warm wall ({:.4}) should dry much faster than cold wall ({:.4})",
            warm.mean_moisture(),
            cold.mean_moisture()
        );
    }

    // -----------------------------------------------------------------------
    // Additional behavioural, trait & error-path tests
    // -----------------------------------------------------------------------

    /// Anisotropic paper grain wicks ink significantly wider horizontally than vertically.
    #[test]
    fn grain_anisotropy_wicks_faster_along_x() {
        let catalog_paper = simbiguity_materials::find("paper").unwrap();
        let mat = SheetMaterial::from_material(catalog_paper, 0.12e-3)
            .unwrap()
            .with_grain_anisotropy(3.2, 0.55)
            .unwrap();
        let mut sheet = Sheet::new(31, 31, 1.5e-3, mat)
            .unwrap()
            .with_evaporation(false);
        let (pw, ph) = sheet.physical_size();
        sheet
            .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 4.0e-9, 1.0, 3.0e-3)
            .unwrap();
        for _ in 0..60 {
            sheet.step_seconds(1.5);
        }
        let cx = 15.0;
        let cy = 15.0;
        let (mut vx, mut vy, mut wsum) = (0.0, 0.0, 0.0);
        for y in 0..31 {
            for x in 0..31 {
                let w = sheet.moisture_content(x, y);
                wsum += w;
                vx += w * (x as f64 - cx).powi(2);
                vy += w * (y as f64 - cy).powi(2);
            }
        }
        assert!(wsum > 0.0);
        let aspect = (vx / vy).sqrt();
        assert!(
            aspect > 1.5,
            "expected anisotropic horizontal spread aspect > 1.5, got {aspect:.2}"
        );
    }

    /// Snapshot and restore replay the exact same SheetState bit-identically through Simulation::step.
    #[test]
    fn simulation_and_snapshot_replay_identically() {
        let mut sheet = Sheet::from_catalog(13, 13, 2.0e-3, 0.3e-3, "paper").unwrap();
        let (pw, ph) = sheet.physical_size();
        sheet.set_air(AmbientAir::ROOM).unwrap();
        sheet.set_evaporation(true);
        sheet.apply(MoistureInput::SetAir(AmbientAir::ROOM));
        sheet.apply(MoistureInput::SetEvaporation(true));
        sheet.apply(MoistureInput::DripSolute {
            point: Vec2::new(pw * 0.5, ph * 0.5),
            volume: 8.0e-9,
            concentration: 1.2,
            radius: 4.0e-3,
        });
        assert_eq!(sheet.moisture_grid().len(), 13 * 13);
        assert_eq!(sheet.surface_water_grid().len(), 13 * 13);
        assert_eq!(sheet.mobile_solute_grid().len(), 13 * 13);
        assert_eq!(sheet.surface_solute_grid().len(), 13 * 13);
        let snap = sheet.snapshot();
        for _ in 0..10 {
            sheet.step(Seconds::from_hz(0.5));
        }
        let after_first = sheet.state().clone();

        sheet.restore(&snap);
        for _ in 0..10 {
            sheet.step(Seconds::from_hz(0.5));
        }
        assert_eq!(sheet.state(), &after_first);
    }

    /// Invalid material, grid, air and drip parameters return errors and out-of-bounds queries return 0.
    #[test]
    fn validation_rejects_bad_parameters() {
        assert!(SheetMaterial::porous(-0.1, 1e-4, 0.1, 1e-3).is_err());
        assert!(SheetMaterial::porous(0.5, -1.0, 0.4, 1e-3).is_err());
        assert!(SheetMaterial::porous(0.4, 1e-4, 0.6, 1e-3).is_err());
        assert!(SheetMaterial::porous(0.4, 1e-4, 0.3, 0.0).is_err());
        assert!(SheetMaterial::non_porous(1e-3)
            .unwrap()
            .with_grain_anisotropy(0.0, 1.0)
            .is_err());

        let mat = SheetMaterial::non_porous(1e-3).unwrap();
        assert!(Sheet::new(0, 5, 1e-3, mat).is_err());
        assert!(Sheet::new(5, 0, 1e-3, mat).is_err());
        assert!(Sheet::new(5, 5, 0.0, mat).is_err());
        assert!(Sheet::from_catalog(5, 5, 1e-3, 1e-3, "unobtainium").is_err());

        assert!(AmbientAir::new(20.0, 1.2).is_err());
        assert!(AmbientAir::new(200.0, 0.5).is_err());
        assert!(AmbientAir::ROOM.with_mass_transfer_coeff(-1.0).is_err());

        let mut sheet = Sheet::new(5, 5, 1e-3, mat).unwrap();
        assert_eq!(
            sheet.wet_at(Vec2::new(1.0, 0.0), 1e-9),
            Err(MoistureError::OutOfBounds)
        );
        assert!(sheet.wet_at(Vec2::new(0.002, 0.002), -1.0).is_err());
        assert!(sheet.wet_uniform(1.5).is_err());
        // Out-of-bounds queries safely return 0.
        assert_eq!(sheet.moisture_content(99, 99), 0.0);
        assert_eq!(sheet.surface_water(99, 99), 0.0);
        assert_eq!(sheet.stain(99, 99), 0.0);
    }

    /// Evaporating a solute-bearing surface bead on glass deposits all dissolved solute into stain.
    #[test]
    fn surface_beads_evaporate_and_deposit_solute() {
        let mut glass = Sheet::from_catalog(9, 9, 2.0e-3, 0.4e-3, "glass")
            .unwrap()
            .with_air(AmbientAir::WARM_DRY.with_mass_transfer_coeff(1e-6).unwrap())
            .unwrap();
        let (pw, ph) = glass.physical_size();
        glass
            .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 1.0e-9, 1.0, 2.0e-3)
            .unwrap();
        let initial_solute = glass.total_solute();
        for _ in 0..40 {
            glass.step_seconds(10.0);
        }
        assert!(glass.surface_water_volume() < 1e-12);
        let deposited: f64 = glass.stain_grid().iter().sum();
        assert!((deposited - initial_solute).abs() < 1e-9);
    }

    /// `Sheet::apply_sink` removes per-cell pore water volume accurately, clamps at
    /// zero without going negative, and rejects mismatched lengths or negative sinks.
    #[test]
    fn apply_sink_removes_pore_water_clamps_and_validates() {
        let mat = SheetMaterial::porous(0.45, 0.5e-3, 0.45, 0.2).unwrap();
        let mut sheet = Sheet::new(4, 3, 0.1, mat).unwrap().with_evaporation(false);
        sheet.wet_uniform(0.8).unwrap();
        let before_vol = sheet.absorbed_water_volume();
        let mut sink = alloc::vec![0.0; 12];
        sink[0] = 0.0002;
        sink[5] = 0.0003;
        let removed = sheet.apply_sink(&sink).unwrap();
        assert!((removed - 0.0005).abs() < 1e-12);
        assert!((sheet.absorbed_water_volume() - (before_vol - 0.0005)).abs() < 1e-12);

        // Requesting more than a cell holds clamps at zero cleanly.
        let mut huge = alloc::vec![0.0; 12];
        huge[0] = 10.0;
        let clamped_removed = sheet.apply_sink(&huge).unwrap();
        assert!(clamped_removed > 0.0);
        assert_eq!(sheet.moisture_content(0, 0), 0.0);

        // Rejects wrong length and negative/NaN values.
        assert!(sheet.apply_sink(&[0.0; 3]).is_err());
        let mut neg = alloc::vec![0.0; 12];
        neg[1] = -0.01;
        assert!(sheet.apply_sink(&neg).is_err());
        neg[1] = f64::NAN;
        assert!(sheet.apply_sink(&neg).is_err());
    }
}
